"""LombokDownload — Python bindings for the Rust download engine.

Example:
    from lombokdownload import LombokDownloader

    dl = LombokDownloader(max_concurrent_files=4)
    outcome = dl.download("https://example.com/big.iso", "./downloads")
    print(outcome["bytes"], outcome["sha256_verified"])
"""

from ._native import LombokDownloader, engine_version

__all__ = ["LombokDownloader", "engine_version"]
__version__ = engine_version()
