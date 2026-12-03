//! Python bindings for `spikes/spike-15-routing-tfidf/pure_bridge.py`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

#![cfg_attr(not(feature = "python"), allow(dead_code))]
#![allow(clippy::too_many_arguments)]

use pyo3::prelude::*;

pub mod js;
pub mod port;
pub mod pyconv;
pub mod pynum;

#[allow(unused_imports)]
use pynum::Num;

fn error(message: String) -> PyErr {
    use pyo3::exceptions as e;
    /// `Err("Kind: text")` for a `Kind` the match below does not know: a built-in exception's name or
    /// `package.module.Class`, called with the text. None when it names no `Exception` subclass or the
    /// class cannot be made from the text alone (its constructor takes more arguments).
    fn named_error(kind: &str, text: &str) -> Option<PyErr> {
        Python::attach(|py| {
            // Each dotted part must be a Python identifier, by Python's own rules (`str.isidentifier`).
            let identifier = |part: &str| {
                pyo3::types::PyString::new(py, part)
                    .call_method0("isidentifier")
                    .and_then(|ok| ok.extract::<bool>())
                    .unwrap_or(false)
            };
            if !kind.split('.').all(identifier) {
                return None;
            }
            let (module, name) = kind.rsplit_once('.').unwrap_or(("builtins", kind));
            let class = py.import(module).ok()?.getattr(name).ok()?;
            let class = class.cast_into::<pyo3::types::PyType>().ok()?;
            if !class
                .is_subclass_of::<pyo3::exceptions::PyException>()
                .ok()?
            {
                return None;
            }
            let value = class.call1((text,)).ok()?;
            if !value.is_instance(&class).ok()? {
                return None;
            }
            Some(PyErr::from_value(value))
        })
    }
    let (kind, text) = message.split_once(": ").unwrap_or(("", message.as_str()));
    let text = text.to_string();
    match kind {
        "TypeError" => e::PyTypeError::new_err(text),
        "KeyError" => e::PyKeyError::new_err(text),
        "IndexError" => e::PyIndexError::new_err(text),
        "OverflowError" => e::PyOverflowError::new_err(text),
        "ZeroDivisionError" => e::PyZeroDivisionError::new_err(text),
        "AttributeError" => e::PyAttributeError::new_err(text),
        "RuntimeError" => e::PyRuntimeError::new_err(text),
        "NotImplementedError" => e::PyNotImplementedError::new_err(text),
        "LookupError" => e::PyLookupError::new_err(text),
        "ArithmeticError" => e::PyArithmeticError::new_err(text),
        "UnicodeError" => e::PyUnicodeError::new_err(text),
        "ValueError" => e::PyValueError::new_err(text),
        _ => named_error(kind, &text).unwrap_or_else(|| e::PyValueError::new_err(message)),
    }
}

fn tokenize_inner(text: Bound<'_, PyAny>) -> Result<serde_json::Value, String> {
    let text: serde_json::Value = crate::pyconv::FromPy::from_py(&text)?;
    let out = port::tokenize(text)?;
    Ok(out)
}

/// `tokenize`.
#[pyfunction]
#[pyo3(name = "tokenize", signature = (text))]
fn tokenize(py: Python<'_>, text: Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
    tokenize_inner(text)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::to_py(&v, py))
}

fn tfidf_vector_inner(
    tokens: Bound<'_, PyAny>,
    idf: Bound<'_, PyAny>,
) -> Result<serde_json::Value, String> {
    let tokens: serde_json::Value = crate::pyconv::FromPy::from_py(&tokens)?;
    let idf: serde_json::Value = crate::pyconv::FromPy::from_py(&idf)?;
    let out = port::tfidf_vector(tokens, idf)?;
    Ok(out)
}

/// `tfidf_vector`.
#[pyfunction]
#[pyo3(name = "tfidf_vector", signature = (tokens, idf))]
fn tfidf_vector(
    py: Python<'_>,
    tokens: Bound<'_, PyAny>,
    idf: Bound<'_, PyAny>,
) -> PyResult<Py<PyAny>> {
    tfidf_vector_inner(tokens, idf)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::to_py(&v, py))
}

fn cosine_inner(a: Bound<'_, PyAny>, b: Bound<'_, PyAny>) -> Result<serde_json::Value, String> {
    let a: serde_json::Value = crate::pyconv::FromPy::from_py(&a)?;
    let b: serde_json::Value = crate::pyconv::FromPy::from_py(&b)?;
    let out = port::cosine(a, b)?;
    Ok(out)
}

/// `cosine`.
#[pyfunction]
#[pyo3(name = "cosine", signature = (a, b))]
fn cosine(py: Python<'_>, a: Bound<'_, PyAny>, b: Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
    cosine_inner(a, b)
        .map_err(error)
        .and_then(|v| crate::pyconv::ToPy::to_py(&v, py))
}

#[cfg(feature = "python")]
#[pymodule]
#[pyo3(name = "_native")]
fn native_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(tokenize, m)?)?;
    m.add_function(wrap_pyfunction!(tfidf_vector, m)?)?;
    m.add_function(wrap_pyfunction!(cosine, m)?)?;
    Ok(())
}
