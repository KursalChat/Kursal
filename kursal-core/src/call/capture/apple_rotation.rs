use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVCaptureDevice, AVCaptureDeviceRotationCoordinator, AVCaptureVideoDataOutput, AVMediaTypeVideo,
};
use objc2_foundation::{
    NSKeyValueObservingOptions, NSObject, NSObjectNSKeyValueObserverRegistration, NSObjectProtocol,
    NSString, ns_string,
};
use std::ffi::c_void;

fn key_path() -> &'static NSString {
    ns_string!("videoRotationAngleForHorizonLevelCapture")
}

pub struct ObserverIvars {
    coordinator: Retained<AVCaptureDeviceRotationCoordinator>,
    output: Retained<AVCaptureVideoDataOutput>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "KursalRotationObserver"]
    #[ivars = ObserverIvars]
    struct Observer;

    unsafe impl NSObjectProtocol for Observer {}

    impl Observer {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_value(
            &self,
            _key_path: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&AnyObject>,
            _context: *mut c_void,
        ) {
            let ivars = self.ivars();
            unsafe { apply(&ivars.coordinator, &ivars.output) };
        }
    }
);

impl Observer {
    fn new(
        coordinator: Retained<AVCaptureDeviceRotationCoordinator>,
        output: Retained<AVCaptureVideoDataOutput>,
    ) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ObserverIvars {
            coordinator,
            output,
        });
        unsafe { msg_send![super(this), init] }
    }
}

pub struct Rotation {
    observer: Retained<Observer>,
    pub quarter_turn: bool,
}

struct MainQueueObserver(Retained<Observer>);

unsafe impl Send for MainQueueObserver {}

impl Rotation {
    pub fn start(
        device: &AVCaptureDevice,
        output: &Retained<AVCaptureVideoDataOutput>,
    ) -> Option<Self> {
        AnyClass::get(c"AVCaptureDeviceRotationCoordinator")?;
        unsafe {
            let coordinator = AVCaptureDeviceRotationCoordinator::initWithDevice_previewLayer(
                AVCaptureDeviceRotationCoordinator::alloc(),
                device,
                None,
            );
            let quarter_turn = apply(&coordinator, output);
            let observer = Observer::new(coordinator.clone(), output.clone());
            coordinator.addObserver_forKeyPath_options_context(
                &observer,
                key_path(),
                NSKeyValueObservingOptions::New,
                std::ptr::null_mut(),
            );
            Some(Self {
                observer,
                quarter_turn,
            })
        }
    }
}

impl Drop for Rotation {
    fn drop(&mut self) {
        let observer = MainQueueObserver(self.observer.clone());
        DispatchQueue::main().exec_async(move || {
            let observer = observer;
            unsafe {
                observer
                    .0
                    .ivars()
                    .coordinator
                    .removeObserver_forKeyPath(&observer.0, key_path());
            }
        });
    }
}

unsafe fn apply(
    coordinator: &AVCaptureDeviceRotationCoordinator,
    output: &AVCaptureVideoDataOutput,
) -> bool {
    unsafe {
        let Some(media_type) = AVMediaTypeVideo else {
            return false;
        };
        let Some(connection) = output.connectionWithMediaType(media_type) else {
            return false;
        };
        let angle = coordinator.videoRotationAngleForHorizonLevelCapture();
        if !connection.isVideoRotationAngleSupported(angle) {
            return false;
        }
        connection.setVideoRotationAngle(angle);
        angle == 90.0 || angle == 270.0
    }
}
