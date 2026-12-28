package com.shop.exceptions;

class ThrowsItsOwn {
    static class Checked extends Exception {
        private static final long serialVersionUID = 1;
    }

    static class Unchecked extends RuntimeException {
        private static final long serialVersionUID = 1;
    }

    void run(boolean checked) throws Checked {
        if (checked) {
            throw new Checked();
        }
        throw new Unchecked();
    }

    void state() {
        throw new IllegalStateException("specific");
    }
}
