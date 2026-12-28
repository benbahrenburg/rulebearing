package com.shop.deprecated;

class UsesCurrent {
    int run() {
        new Api();
        Api.replacement();
        return Api.current;
    }
}
