//! Python bindings for the LombokDownload engine (PyO3).
//!
//! Exposed as `lombokdownload._native` via maturin and re-exported by
//! `python/lombokdownload/__init__.py` with typing stubs in `__init__.pyi`.

// pyo3 0.22's `#[pymethods]`/`#[pymodule]` expansion contains PyErr -> PyErr
// shim conversions (GilRefs deprecation path) that clippy::useless_conversion
// flags with our signatures as the reported span. Scoped allow, removed once
// pyo3 is bumped past 0.22.
#![allow(clippy::useless_conversion)]

use std::path::PathBuf;

use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

use lombokdownload_core::batch_parser::{parse_csv_batch, parse_txt_batch};
use lombokdownload_core::config::DownloadConfig;
use lombokdownload_core::engine::{DownloadEngine, DownloadOutcome, DownloadRequest};
use lombokdownload_core::DownloadError;

/// Blocking facade over one download engine with its own tokio runtime.
#[pyclass]
struct LombokDownloader {
    rt: tokio::runtime::Runtime,
    engine: DownloadEngine,
}

fn to_pyerr(err: DownloadError) -> PyErr {
    PyErr::new::<PyRuntimeError, _>(err.to_string())
}

fn outcome_to_dict<'py>(
    py: Python<'py>,
    outcome: &DownloadOutcome,
) -> PyResult<Bound<'py, PyDict>> {
    let dict = PyDict::new_bound(py);
    dict.set_item("url", &outcome.url)?;
    dict.set_item("output_path", &outcome.output_path)?;
    dict.set_item("bytes", outcome.bytes)?;
    dict.set_item("duration_secs", outcome.duration_secs)?;
    dict.set_item("avg_speed_bps", outcome.avg_speed_bps)?;
    dict.set_item("resumed", outcome.resumed)?;
    dict.set_item("restarted", outcome.restarted)?;
    dict.set_item("sha256_verified", outcome.sha256_verified)?;
    dict.set_item("segments_used", outcome.segments_used)?;
    Ok(dict)
}

#[pymethods]
impl LombokDownloader {
    /// Creates an engine. Defaults follow the project spec
    /// (`max_concurrent_files = 3` in `1..=16`, `segments_per_file = 4` in
    /// `1..=32`, SSRF protection on).
    #[new]
    #[pyo3(signature = (max_concurrent_files = 3, segments_per_file = 4,
        allow_private_network = false, global_rate_limit_bps = None,
        per_file_rate_limit_bps = None))]
    fn new(
        max_concurrent_files: usize,
        segments_per_file: usize,
        allow_private_network: bool,
        global_rate_limit_bps: Option<u64>,
        per_file_rate_limit_bps: Option<u64>,
    ) -> PyResult<Self> {
        let config = DownloadConfig {
            max_concurrent_files,
            segments_per_file,
            allow_private_network,
            global_rate_limit_bps,
            per_file_rate_limit_bps,
            ..DownloadConfig::default()
        };
        let engine = DownloadEngine::new(config).map_err(to_pyerr)?;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| PyErr::new::<PyRuntimeError, _>(format!("tokio runtime: {e}")))?;
        Ok(Self { rt, engine })
    }

    /// Downloads one URL (blocking; releases the GIL while awaiting).
    #[pyo3(signature = (url, output_dir, connections = None, sha256 = None))]
    fn download(
        &self,
        py: Python<'_>,
        url: String,
        output_dir: String,
        connections: Option<usize>,
        sha256: Option<String>,
    ) -> PyResult<Py<PyAny>> {
        let mut req = DownloadRequest::new(url, PathBuf::from(output_dir));
        req.connections = connections;
        req.sha256 = sha256;
        let engine = self.engine.clone();
        let outcome =
            py.allow_threads(|| self.rt.block_on(engine.download(req)).map_err(to_pyerr))?;
        let dict = outcome_to_dict(py, &outcome)?;
        Ok(dict.into_any().unbind())
    }

    /// Parses `path` (`.csv` or `.txt` by extension) and downloads every
    /// entry with bounded concurrency. Returns the batch summary dict.
    #[pyo3(signature = (path, output_dir))]
    fn download_batch_file(
        &self,
        py: Python<'_>,
        path: String,
        output_dir: String,
    ) -> PyResult<Py<PyAny>> {
        let content = std::fs::read_to_string(&path)
            .map_err(|e| PyErr::new::<PyRuntimeError, _>(format!("cannot read {path}: {e}")))?;
        let parsed = if path.to_ascii_lowercase().ends_with(".csv") {
            parse_csv_batch(&content)
        } else {
            parse_txt_batch(&content)
        }
        .map_err(to_pyerr)?;
        let engine = self.engine.clone();
        let summary = py.allow_threads(|| {
            self.rt
                .block_on(engine.download_batch(&parsed, &PathBuf::from(output_dir)))
                .map_err(to_pyerr)
        })?;
        let dict = PyDict::new_bound(py);
        dict.set_item("total", summary.total)?;
        dict.set_item("succeeded", summary.succeeded)?;
        dict.set_item("failed", summary.failed)?;
        let results = PyList::empty_bound(py);
        for r in &summary.results {
            let item = PyDict::new_bound(py);
            item.set_item("url", &r.url)?;
            item.set_item("output_path", r.output_path.clone())?;
            item.set_item("bytes", r.bytes)?;
            item.set_item("success", r.success)?;
            item.set_item("error", r.error.clone())?;
            item.set_item("duration_secs", r.duration_secs)?;
            results.append(item)?;
        }
        dict.set_item("results", results)?;
        Ok(dict.into_any().unbind())
    }

    /// Resumes a download from an existing `.ldmeta` file.
    fn resume(&self, py: Python<'_>, meta_path: String) -> PyResult<Py<PyAny>> {
        let engine = self.engine.clone();
        let outcome = py.allow_threads(|| {
            self.rt
                .block_on(engine.resume(&PathBuf::from(&meta_path)))
                .map_err(to_pyerr)
        })?;
        let dict = outcome_to_dict(py, &outcome)?;
        Ok(dict.into_any().unbind())
    }

    /// Pauses a running task (state is persisted for a later resume).
    fn pause_task(&self, _py: Python<'_>, task_id: u64) -> PyResult<()> {
        self.engine.pause_task(task_id).map_err(to_pyerr)
    }

    /// Resumes a paused task.
    fn resume_task(&self, _py: Python<'_>, task_id: u64) -> PyResult<()> {
        self.engine.resume_task(task_id).map_err(to_pyerr)
    }

    /// Snapshot of all tracked tasks: list of dicts
    /// (`id`, `url`, `status`, `bytes_done`, `total_bytes`, `output_path`,
    /// `error`).
    fn task_snapshot(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let list = PyList::empty_bound(py);
        for t in self.engine.task_snapshot() {
            let item = PyDict::new_bound(py);
            item.set_item("id", t.id)?;
            item.set_item("url", t.url)?;
            item.set_item("status", format!("{:?}", t.status).to_lowercase())?;
            item.set_item("bytes_done", t.bytes_done)?;
            item.set_item("total_bytes", t.total_bytes)?;
            item.set_item("output_path", t.output_path)?;
            item.set_item("error", t.error)?;
            list.append(item)?;
        }
        Ok(list.into_any().unbind())
    }
}

/// Engine version string.
#[pyfunction]
fn engine_version() -> &'static str {
    lombokdownload_core::VERSION
}

/// `lombokdownload._native` — the compiled extension module.
#[pymodule]
fn _native(py: Python<'_>, module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<LombokDownloader>()?;
    module.add_function(wrap_pyfunction_bound!(engine_version, py)?)?;
    module.add("__version__", lombokdownload_core::VERSION)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_matches_core() {
        assert_eq!(engine_version(), lombokdownload_core::VERSION);
    }
}
