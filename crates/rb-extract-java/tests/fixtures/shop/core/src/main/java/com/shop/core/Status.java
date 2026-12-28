package com.shop.core;

public enum Status {
    OPEN,
    PAID {
        @Override
        boolean isFinal() {
            return true;
        }
    };

    boolean isFinal() {
        return false;
    }
}
