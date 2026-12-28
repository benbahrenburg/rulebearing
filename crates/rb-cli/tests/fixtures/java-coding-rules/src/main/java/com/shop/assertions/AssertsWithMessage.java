package com.shop.assertions;

class AssertsWithMessage {
    void run(int total) {
        assert total >= 0 : "total is " + total;
    }
}
