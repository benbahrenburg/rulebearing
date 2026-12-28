package com.shop.proxy;

class CallsJakarta {
    void run() {
        transactional();
    }

    @jakarta.transaction.Transactional
    void transactional() {}
}
