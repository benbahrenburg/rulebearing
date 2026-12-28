package com.shop.proxy;

class CallsSpring {
    void run() {
        transactional();
    }

    @org.springframework.transaction.annotation.Transactional
    void transactional() {}
}
