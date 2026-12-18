use crate::Result;
use crate::errors::KursalError;
use jni::objects::{JClass, JObject, JValue};
use jni::{Env, jni_sig, jni_str};

pub(crate) fn jvm_err<E: std::fmt::Debug>(env: &Env, prefix: &str, e: E) -> anyhow::Error {
    if env.exception_check() {
        env.exception_describe();
        env.exception_clear();
    }
    anyhow::anyhow!("{prefix}: {e:?}")
}

fn java_vm() -> Result<jni::JavaVM> {
    let ctx = ndk_context::android_context();
    Ok(unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) })
}

pub(crate) fn with_env<T>(f: impl FnOnce(&mut Env) -> anyhow::Result<T>) -> Result<T> {
    java_vm()?
        .attach_current_thread(f)
        .map_err(KursalError::Misc)
}

pub(crate) fn app_context<'a>(env: &Env<'a>) -> JObject<'a> {
    unsafe {
        JObject::from_raw(
            env,
            ndk_context::android_context().context() as jni::sys::jobject,
        )
    }
}

pub(crate) fn load_class<'a>(env: &mut Env<'a>, class_name: &str) -> anyhow::Result<JClass<'a>> {
    let context = app_context(env);
    let loader = env
        .call_method(
            &context,
            jni_str!("getClassLoader"),
            jni_sig!("()Ljava/lang/ClassLoader;"),
            &[],
        )
        .map_err(|e| jvm_err(env, "getClassLoader", e))?
        .l()
        .map_err(|e| anyhow::anyhow!("classloader.l: {e:?}"))?;

    let name = env
        .new_string(class_name)
        .map_err(|e| jvm_err(env, "class name", e))?;

    let class = env
        .call_method(
            loader,
            jni_str!("loadClass"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
            &[JValue::Object(&name)],
        )
        .map_err(|e| jvm_err(env, "loadClass", e))?
        .l()
        .map_err(|e| anyhow::anyhow!("class.l: {e:?}"))?;

    Ok(unsafe { JClass::from_raw(env, class.as_raw()) })
}
