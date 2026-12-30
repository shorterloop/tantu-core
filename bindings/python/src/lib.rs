use pyo3::prelude::*;
use tantu_bridge::Session;

#[pyclass]
struct Handle(Session);

#[pymethods]
impl Handle {
    #[new]
    fn new() -> Self {
        Self(Session::default())
    }

    fn call(&mut self, py: Python<'_>, request: String) -> String {
        py.detach(|| self.0.call(&request))
    }
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Handle>()
}
