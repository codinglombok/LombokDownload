# Type stubs for the compiled `lombokdownload._native` module.

from typing import Any, Optional

class LombokDownloader:
    def __init__(
        self,
        max_concurrent_files: int = 3,
        segments_per_file: int = 4,
        allow_private_network: bool = False,
        global_rate_limit_bps: Optional[int] = None,
        per_file_rate_limit_bps: Optional[int] = None,
    ) -> None: ...

    def download(
        self,
        url: str,
        output_dir: str,
        connections: Optional[int] = None,
        sha256: Optional[str] = None,
    ) -> dict[str, Any]:
        """Blocking multi-segment download; returns an outcome dict."""

    def download_batch_file(self, path: str, output_dir: str) -> dict[str, Any]:
        """Download all entries of a .txt/.csv batch; returns a summary dict."""

    def resume(self, meta_path: str) -> dict[str, Any]:
        """Resume a download from its .ldmeta file."""

    def pause_task(self, task_id: int) -> None: ...
    def resume_task(self, task_id: int) -> None: ...

    def task_snapshot(self) -> list[dict[str, Any]]: ...

def engine_version() -> str: ...
