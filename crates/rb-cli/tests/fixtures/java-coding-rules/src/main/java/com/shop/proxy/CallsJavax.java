package com.shop.proxy;

class CallsJavax {
    void run() {
        transactional();
    }

    @javax.transaction.Transactional
    void transactional() {}
}
