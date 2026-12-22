//! The calls that Kotlin sees, in `Core.kt`. They pass bytes, because Java's own UTF-8 differs from
//! the standard for emoji.

use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JObject};

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ericrolph_resetbell_Core_sources<'a>(
    env: JNIEnv<'a>,
    _class: JClass<'a>,
) -> JByteArray<'a> {
    to_java(&env, Some(super::sources()))
}

/// Returns null on failure.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ericrolph_resetbell_Core_process<'a>(
    env: JNIEnv<'a>,
    _class: JClass<'a>,
    input: JByteArray<'a>,
) -> JByteArray<'a> {
    let input = env.convert_byte_array(&input).unwrap_or_default();
    // A panic must not cross into Java.
    let output = std::panic::catch_unwind(|| super::process(&String::from_utf8_lossy(&input)));
    to_java(&env, output.ok().and_then(Result::ok))
}

fn to_java<'a>(env: &JNIEnv<'a>, text: Option<String>) -> JByteArray<'a> {
    text.and_then(|text| env.byte_array_from_slice(text.as_bytes()).ok())
        .unwrap_or_else(|| JObject::null().into())
}
