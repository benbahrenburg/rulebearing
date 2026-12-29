package com.shop.proxy;

class CallsAnother {
    void run(CallsSpring other) {
        other.transactional();
        plain();
    }

    void plain() {}
}
