package com.shop.plain;

/** Compiled with -g:none: no SourceFile, no lines. */
class Plain {
    private int secret;

    Runnable task() {
        return new Runnable() {
            @Override
            public void run() {
                secret++;
            }
        };
    }
}
