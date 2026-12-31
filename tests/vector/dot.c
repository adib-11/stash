// Exact reference for the generated little-endian float32 fixtures only.
#include <sqlite3ext.h>
#include <string.h>
SQLITE_EXTENSION_INIT1

static void dot(sqlite3_context *ctx, int argc, sqlite3_value **v) {
    const unsigned char *a = sqlite3_value_blob(v[0]);
    const unsigned char *b = sqlite3_value_blob(v[1]);
    if (!a || !b || sqlite3_value_bytes(v[0]) != 1536 || sqlite3_value_bytes(v[1]) != 1536)
        return;
    float sum = 0;
    for (int i = 0; i < 1536; i += 4) {
        float x, y;
        memcpy(&x, a + i, 4);
        memcpy(&y, b + i, 4);
        sum += x * y;
    }
    sqlite3_result_double(ctx, sum);
}

int sqlite3_extension_init(sqlite3 *db, char **err, const sqlite3_api_routines *api) {
    SQLITE_EXTENSION_INIT2(api);
    return sqlite3_create_function(db, "dot", 2, SQLITE_UTF8 | SQLITE_DETERMINISTIC,
                                   0, dot, 0, 0);
}
