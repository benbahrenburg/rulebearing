package com.shop.exceptions;

class Throws {
    void exception() throws Exception {
        throw new Exception("generic");
    }

    static class ThrowsRuntime {
        void runtime() {
            throw new RuntimeException("generic");
        }
    }

    static class ThrowsThrowable extends Throwable {
        private static final long serialVersionUID = 1;
    }
}
