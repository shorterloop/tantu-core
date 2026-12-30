use napi::bindgen_prelude::External;
use napi_derive::napi;
use tantu_bridge::Session;

#[napi]
pub fn create_handle() -> External<Session> {
    External::new(Session::default())
}

#[napi]
pub fn call(handle: &mut External<Session>, request: String) -> String {
    handle.call(&request)
}
