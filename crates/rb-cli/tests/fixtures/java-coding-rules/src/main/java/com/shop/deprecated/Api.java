package com.shop.deprecated;

class Api {
    @Deprecated static int field;
    static int current;

    @Deprecated
    Api(int old) {
        current = old;
    }

    Api() {
        current = 0;
    }

    @Deprecated
    static void method() {}

    static void replacement() {}
}
