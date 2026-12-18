use crate::call::ios_audio;
use crate::call::native::{NativeAction, dispatch};
use crate::messaging::enums::MessageId;
use crate::sync::LockExt;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, define_class, msg_send};
use objc2_avf_audio::AVAudioSession;
use objc2_call_kit::{
    CXAction, CXAnswerCallAction, CXCallController, CXCallEndedReason, CXCallUpdate,
    CXEndCallAction, CXErrorCodeIncomingCallError, CXHandle, CXHandleType, CXProvider,
    CXProviderConfiguration, CXProviderDelegate, CXSetHeldCallAction, CXSetMutedCallAction,
    CXStartCallAction,
};
use objc2_foundation::{NSError, NSNumber, NSObject, NSObjectProtocol, NSSet, NSString, NSUUID};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};

static ENABLED: AtomicBool = AtomicBool::new(false);
static CURRENT: Mutex<Option<[u8; 16]>> = Mutex::new(None);

struct Call {
    id: [u8; 16],
    name: String,
    incoming: bool,
    answered: bool,
    muted: bool,
    silenced: bool,
    connected: bool,
}

impl Call {
    fn end_action(&self) -> NativeAction {
        if self.answered {
            NativeAction::Hangup
        } else {
            NativeAction::Decline
        }
    }
}

struct State {
    provider: Retained<CXProvider>,
    controller: Retained<CXCallController>,
    _delegate: Retained<Delegate>,
    call: Option<Call>,
    own_mutes: Vec<[u8; 16]>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "KursalCallKitDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl CXProviderDelegate for Delegate {
        #[unsafe(method(providerDidReset:))]
        fn did_reset(&self, _provider: &CXProvider) {
            reset();
        }

        #[unsafe(method(provider:performStartCallAction:))]
        fn perform_start(&self, provider: &CXProvider, action: &CXStartCallAction) {
            start_action(provider, action);
        }

        #[unsafe(method(provider:performAnswerCallAction:))]
        fn perform_answer(&self, _provider: &CXProvider, action: &CXAnswerCallAction) {
            answer_action(action);
        }

        #[unsafe(method(provider:performEndCallAction:))]
        fn perform_end(&self, _provider: &CXProvider, action: &CXEndCallAction) {
            end_action(action);
        }

        #[unsafe(method(provider:performSetHeldCallAction:))]
        fn perform_held(&self, _provider: &CXProvider, action: &CXSetHeldCallAction) {
            unsafe { action.fail() };
        }

        #[unsafe(method(provider:performSetMutedCallAction:))]
        fn perform_muted(&self, _provider: &CXProvider, action: &CXSetMutedCallAction) {
            muted_action(action);
        }

        #[unsafe(method(provider:didActivateAudioSession:))]
        fn did_activate(&self, _provider: &CXProvider, _session: &AVAudioSession) {
            ios_audio::callkit_activated();
        }

        #[unsafe(method(provider:didDeactivateAudioSession:))]
        fn did_deactivate(&self, _provider: &CXProvider, _session: &AVAudioSession) {
            ios_audio::callkit_deactivated();
        }
    }
);

impl Delegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

pub(crate) fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        ENABLED.store(true, Ordering::Relaxed);
        DispatchQueue::main().exec_async(setup);
    });
}

pub(crate) fn has_call() -> bool {
    CURRENT.lock_recover().is_some()
}

pub(crate) fn incoming(call_id: MessageId, caller: &str) -> bool {
    if !ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    let id = call_id.0;
    *CURRENT.lock_recover() = Some(id);
    let name = caller.to_owned();
    DispatchQueue::main().exec_async(move || report_incoming(id, &name));
    true
}

pub(crate) fn outgoing(call_id: MessageId, callee: &str) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let id = call_id.0;
    *CURRENT.lock_recover() = Some(id);
    let name = callee.to_owned();
    DispatchQueue::main().exec_async(move || start_outgoing(id, &name));
}

pub(crate) fn connected(call_id: MessageId) {
    if !has_call() {
        return;
    }
    let id = call_id.0;
    DispatchQueue::main().exec_async(move || mark_connected(id));
}

pub(crate) fn ended(call_id: MessageId, local: bool) {
    let id = call_id.0;
    clear_current(id);
    DispatchQueue::main().exec_async(move || finish(id, local));
}

pub(crate) fn set_muted(muted: bool) {
    if !has_call() {
        return;
    }
    DispatchQueue::main().exec_async(move || sync_muted(muted));
}

fn setup() {
    let config = unsafe { CXProviderConfiguration::new() };
    let generic = NSNumber::numberWithInteger(CXHandleType::Generic.0);
    unsafe {
        config.setMaximumCallGroups(1);
        config.setMaximumCallsPerCallGroup(1);
        config.setIncludesCallsInRecents(false);
        config.setSupportsVideo(false);
        config.setSupportedHandleTypes(&NSSet::from_retained_slice(&[generic]));
    }
    let provider = unsafe { CXProvider::initWithConfiguration(CXProvider::alloc(), &config) };
    let delegate = Delegate::new();
    unsafe { provider.setDelegate_queue(Some(ProtocolObject::from_ref(&*delegate)), None) };
    let controller = unsafe { CXCallController::new() };
    STATE.set(Some(State {
        provider,
        controller,
        _delegate: delegate,
        call: None,
        own_mutes: Vec::new(),
    }));
}

fn clear_current(id: [u8; 16]) {
    let mut current = CURRENT.lock_recover();
    if *current == Some(id) {
        *current = None;
    }
}

fn handle(name: &str) -> Retained<CXHandle> {
    unsafe {
        CXHandle::initWithType_value(
            CXHandle::alloc(),
            CXHandleType::Generic,
            &NSString::from_str(name),
        )
    }
}

fn call_update(name: &str) -> Retained<CXCallUpdate> {
    let update = unsafe { CXCallUpdate::new() };
    unsafe {
        update.setRemoteHandle(Some(&handle(name)));
        update.setLocalizedCallerName(Some(&NSString::from_str(name)));
        update.setHasVideo(false);
        update.setSupportsHolding(false);
        update.setSupportsGrouping(false);
        update.setSupportsUngrouping(false);
        update.setSupportsDTMF(false);
    }
    update
}

fn begin(id: [u8; 16], name: &str, incoming: bool) -> Option<Retained<CXProvider>> {
    let started = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        let stale = state.call.replace(Call {
            id,
            name: name.to_owned(),
            incoming,
            answered: !incoming,
            muted: false,
            silenced: false,
            connected: false,
        });
        state.own_mutes.clear();
        Some((state.provider.clone(), stale.filter(|c| c.id != id)))
    });
    let Some((provider, stale)) = started else {
        clear_current(id);
        return None;
    };
    if let Some(stale) = stale {
        unsafe {
            provider.reportCallWithUUID_endedAtDate_reason(
                &NSUUID::from_bytes(stale.id),
                None,
                CXCallEndedReason::Failed,
            );
        }
    }
    Some(provider)
}

fn forget(id: [u8; 16]) {
    STATE.with_borrow_mut(|state| {
        if let Some(state) = state.as_mut()
            && state.call.as_ref().is_some_and(|c| c.id == id)
        {
            state.call = None;
        }
    });
    clear_current(id);
}

fn report_incoming(id: [u8; 16], name: &str) {
    let Some(provider) = begin(id, name, true) else {
        crate::call::native::native_ui_failed(id);
        return;
    };
    let completion = RcBlock::new(move |error: *mut NSError| {
        let Some(code) = unsafe { error.as_ref() }.map(NSError::code) else {
            return;
        };
        DispatchQueue::main().exec_async(move || incoming_refused(id, code));
    });
    unsafe {
        provider.reportNewIncomingCallWithUUID_update_completion(
            &NSUUID::from_bytes(id),
            &call_update(name),
            &completion,
        );
    }
}

fn incoming_refused(id: [u8; 16], code: isize) {
    let filtered = code == CXErrorCodeIncomingCallError::FilteredByDoNotDisturb.0
        || code == CXErrorCodeIncomingCallError::FilteredByBlockList.0;
    if filtered {
        silence(id);
        return;
    }
    log::warn!("[call] CallKit refused incoming call ({code}), using in-app ringing");
    ENABLED.store(false, Ordering::Relaxed);
    forget(id);
    crate::call::native::native_ui_failed(id);
}

fn silence(id: [u8; 16]) {
    STATE.with_borrow_mut(|state| {
        if let Some(call) = state
            .as_mut()
            .and_then(|s| s.call.as_mut())
            .filter(|c| c.id == id)
        {
            call.silenced = true;
        }
    });
}

fn start_outgoing(id: [u8; 16], name: &str) {
    if begin(id, name, false).is_none() {
        return;
    }
    request_start(id, name);
}

fn request_start(id: [u8; 16], name: &str) {
    let action = unsafe {
        CXStartCallAction::initWithCallUUID_handle(
            CXStartCallAction::alloc(),
            &NSUUID::from_bytes(id),
            &handle(name),
        )
    };
    unsafe { action.setVideo(false) };
    request(&action, Some(id));
}

fn request(action: &CXAction, forget_on_failure: Option<[u8; 16]>) {
    let Some(controller) = STATE.with_borrow(|state| Some(state.as_ref()?.controller.clone()))
    else {
        return;
    };
    let completion = RcBlock::new(move |error: *mut NSError| {
        let Some(code) = unsafe { error.as_ref() }.map(NSError::code) else {
            return;
        };
        log::warn!("[call] CallKit transaction failed ({code})");
        if let Some(id) = forget_on_failure {
            DispatchQueue::main().exec_async(move || forget(id));
        }
    });
    unsafe { controller.requestTransactionWithAction_completion(action, &completion) };
}

fn mark_connected(id: [u8; 16]) {
    enum Next {
        Answer,
        Connected(Retained<CXProvider>),
        Start(String),
    }
    let next = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        let call = state.call.as_mut().filter(|c| c.id == id)?;
        call.connected = true;
        if call.silenced {
            call.silenced = false;
            call.incoming = false;
            call.answered = true;
            return Some(Next::Start(call.name.clone()));
        }
        if !call.incoming {
            return Some(Next::Connected(state.provider.clone()));
        }
        if call.answered {
            return None;
        }
        call.answered = true;
        Some(Next::Answer)
    });
    let uuid = NSUUID::from_bytes(id);
    match next {
        Some(Next::Connected(provider)) => unsafe {
            provider.reportOutgoingCallWithUUID_connectedAtDate(&uuid, None);
        },
        Some(Next::Answer) => {
            let action =
                unsafe { CXAnswerCallAction::initWithCallUUID(CXAnswerCallAction::alloc(), &uuid) };
            request(&action, None);
        }
        Some(Next::Start(name)) => request_start(id, &name),
        None => {}
    }
}

fn finish(id: [u8; 16], local: bool) {
    let taken = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        if state.call.as_ref()?.id != id {
            return None;
        }
        Some((state.provider.clone(), state.call.take()?))
    });
    let Some((provider, call)) = taken else {
        return;
    };
    if call.silenced {
        return;
    }
    let uuid = NSUUID::from_bytes(id);
    if local {
        let action = unsafe { CXEndCallAction::initWithCallUUID(CXEndCallAction::alloc(), &uuid) };
        request(&action, None);
        return;
    }
    let reason = if call.answered {
        CXCallEndedReason::RemoteEnded
    } else {
        CXCallEndedReason::Unanswered
    };
    unsafe { provider.reportCallWithUUID_endedAtDate_reason(&uuid, None, reason) };
}

fn sync_muted(muted: bool) {
    let target = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        let call = state.call.as_mut()?;
        if call.muted == muted {
            return None;
        }
        call.muted = muted;
        let action = unsafe {
            CXSetMutedCallAction::initWithCallUUID_muted(
                CXSetMutedCallAction::alloc(),
                &NSUUID::from_bytes(call.id),
                muted,
            )
        };
        state.own_mutes.push(unsafe { action.UUID() }.as_bytes());
        Some(action)
    });
    if let Some(action) = target {
        request(&action, None);
    }
}

fn start_action(provider: &CXProvider, action: &CXStartCallAction) {
    let uuid = unsafe { action.callUUID() };
    let id = uuid.as_bytes();
    let call = STATE.with_borrow(|state| {
        let call = state.as_ref()?.call.as_ref()?;
        (call.id == id && !call.incoming).then(|| (call.name.clone(), call.connected))
    });
    let Some((name, connected)) = call else {
        unsafe { action.fail() };
        return;
    };
    ios_audio::configure_voice_session();
    unsafe {
        action.fulfill();
        provider.reportCallWithUUID_updated(&uuid, &call_update(&name));
        provider.reportOutgoingCallWithUUID_startedConnectingAtDate(&uuid, None);
        if connected {
            provider.reportOutgoingCallWithUUID_connectedAtDate(&uuid, None);
        }
    }
}

fn answer_action(action: &CXAnswerCallAction) {
    let id = unsafe { action.callUUID() }.as_bytes();
    let fresh = STATE.with_borrow_mut(|state| {
        let call = state.as_mut()?.call.as_mut().filter(|c| c.id == id)?;
        let fresh = !call.answered;
        call.answered = true;
        Some(fresh)
    });
    let Some(fresh) = fresh else {
        unsafe { action.fail() };
        return;
    };
    ios_audio::configure_voice_session();
    if fresh {
        dispatch(NativeAction::Answer);
    }
    unsafe { action.fulfill() };
}

fn end_action(action: &CXEndCallAction) {
    let id = unsafe { action.callUUID() }.as_bytes();
    let call = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        if state.call.as_ref()?.id != id {
            return None;
        }
        state.call.take()
    });
    if let Some(call) = call {
        clear_current(call.id);
        dispatch(call.end_action());
    }
    unsafe { action.fulfill() };
}

fn muted_action(action: &CXSetMutedCallAction) {
    let action_id = unsafe { action.UUID() }.as_bytes();
    let call_id = unsafe { action.callUUID() }.as_bytes();
    let muted = unsafe { action.isMuted() };
    let from_system = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        if let Some(i) = state.own_mutes.iter().position(|o| *o == action_id) {
            state.own_mutes.swap_remove(i);
            return Some(false);
        }
        let call = state.call.as_mut().filter(|c| c.id == call_id)?;
        call.muted = muted;
        Some(true)
    });
    match from_system {
        Some(true) => {
            dispatch(NativeAction::Mute(muted));
            unsafe { action.fulfill() };
        }
        Some(false) => unsafe { action.fulfill() },
        None => unsafe { action.fail() },
    }
}

fn reset() {
    let call = STATE.with_borrow_mut(|state| state.as_mut()?.call.take());
    if let Some(call) = call {
        clear_current(call.id);
        dispatch(call.end_action());
    }
    ios_audio::callkit_deactivated();
}
