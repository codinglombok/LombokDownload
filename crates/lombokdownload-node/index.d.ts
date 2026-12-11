// Type surface of @codinglombok/lombokdownload (hand-maintained mirror of
// crates/lombokdownload-node/src/lib.rs).

export interface DownloadResult {
  url: string;
  outputPath: string;
  bytes: number;
  durationSecs: number;
  avgSpeedBps: number;
  resumed: boolean;
  restarted: boolean;
  sha256Verified: boolean;
  segmentsUsed: number;
}

export interface FileResult {
  url: string;
  outputPath?: string | null;
  bytes: number;
  success: boolean;
  error?: string | null;
  durationSecs: number;
}

export interface BatchResult {
  total: number;
  succeeded: number;
  failed: number;
  results: FileResult[];
}

export interface TaskSnapshot {
  id: number;
  url: string;
  status: string;
  bytesDone: number;
  totalBytes?: number | null;
  outputPath?: string | null;
  error?: string | null;
}

export declare class Downloader {
  constructor(
    maxConcurrentFiles?: number,
    segmentsPerFile?: number,
    allowPrivateNetwork?: boolean,
    globalRateLimitBps?: number | null,
    perFileRateLimitBps?: number | null,
  );
  download(
    url: string,
    output_dir: string,
    connections?: number | null,
    sha256?: string | null,
  ): Promise<DownloadResult>;
  downloadBatchFile(path: string, output_dir: string): Promise<BatchResult>;
  resume(meta_path: string): Promise<DownloadResult>;
  pauseTask(task_id: number): void;
  resumeTask(task_id: number): void;
  taskSnapshot(): TaskSnapshot[];
  engineVersion(): string;
}
