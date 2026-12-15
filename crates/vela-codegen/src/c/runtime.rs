//! Runtime prelude for the C bootstrap backend.

pub const PRELUDE: &str = r#"#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    const char* ptr;
    size_t len;
} vela_str;

typedef struct {
    uint8_t* ptr;
    size_t len;
    size_t cap;
} vela_string;

static void vela_string_drop(vela_string* string) {
    free(string->ptr);
    string->ptr = NULL;
    string->len = 0;
    string->cap = 0;
}

static void vela_println(vela_str value) {
    if (value.len > 0) {
        fwrite(value.ptr, 1, value.len, stdout);
    }
    fputc('\n', stdout);
}

static void vela_panic(vela_str message) {
    if (message.len > 0) {
        fwrite(message.ptr, 1, message.len, stderr);
    }
    fputc('\n', stderr);
    abort();
}
"#;
