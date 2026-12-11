/*
 * LombokDownload C-API usage example.
 *
 * Downloads one file and then a whole batch list through the cbindgen
 * generated header. Build (from the repository root, after `cargo build`):
 *
 *   gcc examples/example.c -I crates/lombokdownload-ffi/include \
 *       -L target/debug -llombokdownload_ffi -lpthread -ldl -lm \
 *       -o example
 *   LD_LIBRARY_PATH=target/debug ./example <url> <output-dir> [batch.txt]
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "lombokdownload.h"

static void print_status(const char *what, int rc) {
    printf("%s -> rc=%d", what, rc);
    const char *err = ld_last_error();
    if (err && *err) {
        printf(" (%s)", err);
    }
    printf("\n");
}

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: %s <url> <output-dir> [batch-file]\n", argv[0]);
        return 2;
    }

    /* Loopback/private targets are enabled so the example can run against a
     * local test server; production callers keep this at 0. */
    LdEngine *engine = ld_engine_new(
        /* max_concurrent_files */ 4,
        /* segments_per_file    */ 4,
        /* global_rate_bps      */ 0,
        /* per_file_rate_bps    */ 0,
        /* allow_private_network*/ 1,
        /* log_dir              */ NULL,
        /* log_max_entries      */ 0,
        /* log_max_bytes        */ 0);
    if (!engine) {
        fprintf(stderr, "ld_engine_new failed: %s\n", ld_last_error());
        return 1;
    }

    int rc = ld_download_single(engine, argv[1], argv[2], 4, NULL);
    print_status("ld_download_single", rc);

    if (argc >= 4) {
        rc = ld_engine_enqueue_batch_file(engine, argv[3], argv[2]);
        print_status("ld_engine_enqueue_batch_file", rc);
        if (rc == LD_OK) {
            rc = ld_engine_start(engine);
            print_status("ld_engine_start", rc);
        }
    }

    ld_engine_free(engine);
    return rc == LD_OK ? 0 : 1;
}
