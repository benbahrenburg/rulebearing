package com.shop.injection;

class InjectedByConstructor {
    final Runnable runnable;

    @org.springframework.beans.factory.annotation.Autowired
    InjectedByConstructor(Runnable runnable) {
        this.runnable = runnable;
    }
}
