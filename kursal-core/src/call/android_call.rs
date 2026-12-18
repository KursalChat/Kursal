use crate::call::android_jni::{app_context, jvm_err, load_class, with_env};
use crate::call::native::{NativeAction, dispatch, native_ui_failed};
use crate::messaging::enums::MessageId;
use jni::objects::{JClass, JString, JValue};
use jni::{EnvUnowned, jni_sig, jni_str};

const CLASS: &str = "chat.kursal.CallUi";

pub(crate) fn incoming(call_id: MessageId, caller: &str) -> bool {
    let result = with_env(|env| {
        let class = load_class(env, CLASS)?;
        let context = app_context(env);
        let id = env
            .new_string(hex::encode(call_id.0))
            .map_err(|e| jvm_err(env, "call id", e))?;
        let name = env
            .new_string(caller)
            .map_err(|e| jvm_err(env, "caller name", e))?;
        env.call_static_method(
            class,
            jni_str!("incoming"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Z"),
            &[
                JValue::Object(&context),
                JValue::Object(&id),
                JValue::Object(&name),
            ],
        )
        .map_err(|e| jvm_err(env, "CallUi.incoming", e))?
        .z()
        .map_err(|e| anyhow::anyhow!("CallUi.incoming result: {e:?}"))
    });
    result.unwrap_or_else(|e| {
        log::warn!("[call] native incoming call UI failed: {e}");
        false
    })
}

pub(crate) fn outgoing(call_id: MessageId, callee: &str) {
    let result = with_env(|env| {
        let class = load_class(env, CLASS)?;
        let context = app_context(env);
        let id = env
            .new_string(hex::encode(call_id.0))
            .map_err(|e| jvm_err(env, "call id", e))?;
        let name = env
            .new_string(callee)
            .map_err(|e| jvm_err(env, "callee name", e))?;
        env.call_static_method(
            class,
            jni_str!("outgoing"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V"),
            &[
                JValue::Object(&context),
                JValue::Object(&id),
                JValue::Object(&name),
            ],
        )
        .map_err(|e| jvm_err(env, "CallUi.outgoing", e))?;
        Ok(())
    });
    if let Err(e) = result {
        log::warn!("[call] native outgoing call UI failed: {e}");
    }
}

pub(crate) fn connected(call_id: MessageId) {
    let result = with_env(|env| {
        let class = load_class(env, CLASS)?;
        let id = env
            .new_string(hex::encode(call_id.0))
            .map_err(|e| jvm_err(env, "call id", e))?;
        env.call_static_method(
            class,
            jni_str!("connected"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&id)],
        )
        .map_err(|e| jvm_err(env, "CallUi.connected", e))?;
        Ok(())
    });
    if let Err(e) = result {
        log::warn!("[call] native call connect failed: {e}");
    }
}

pub(crate) fn ended(call_id: MessageId, local: bool) {
    let result = with_env(|env| {
        let class = load_class(env, CLASS)?;
        let id = env
            .new_string(hex::encode(call_id.0))
            .map_err(|e| jvm_err(env, "call id", e))?;
        env.call_static_method(
            class,
            jni_str!("ended"),
            jni_sig!("(Ljava/lang/String;Z)V"),
            &[JValue::Object(&id), JValue::Bool(local)],
        )
        .map_err(|e| jvm_err(env, "CallUi.ended", e))?;
        Ok(())
    });
    if let Err(e) = result {
        log::warn!("[call] native call end failed: {e}");
    }
}

pub(crate) fn set_muted(_muted: bool) {}

#[unsafe(no_mangle)]
pub extern "system" fn Java_chat_kursal_CallUi_nativeAction(
    mut env: EnvUnowned,
    _class: JClass,
    action: JString,
) {
    let _ = env
        .with_env(|env| -> anyhow::Result<()> {
            let action = match action.try_to_string(env)?.as_str() {
                "answer" => NativeAction::Answer,
                "decline" => NativeAction::Decline,
                "hangup" => NativeAction::Hangup,
                other => {
                    log::warn!("[call] unknown native call action {other}");
                    return Ok(());
                }
            };
            dispatch(action);
            Ok(())
        })
        .into_outcome();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_chat_kursal_CallUi_nativeUiFailed(
    mut env: EnvUnowned,
    _class: JClass,
    call_id: JString,
) {
    let _ = env
        .with_env(|env| -> anyhow::Result<()> {
            let id: [u8; 16] = hex::decode(call_id.try_to_string(env)?)?
                .try_into()
                .map_err(|_| anyhow::anyhow!("call id is not 16 bytes"))?;
            native_ui_failed(id);
            Ok(())
        })
        .into_outcome();
}
