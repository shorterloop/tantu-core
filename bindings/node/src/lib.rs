use napi_derive::napi;
use tantu_bridge::Session;

#[napi]
#[derive(Default)]
pub struct Handle(Session);

#[napi]
impl Handle {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn call(&mut self, request: String) -> String {
        self.0.call(&request)
    }
}
