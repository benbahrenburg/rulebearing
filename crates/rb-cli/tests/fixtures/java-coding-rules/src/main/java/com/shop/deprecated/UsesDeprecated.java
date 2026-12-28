package com.shop.deprecated;

class UsesDeprecated {
    static class Class {
        Old old;
    }

    static class Field {
        int read() {
            return Api.field;
        }
    }

    static class Constructor {
        Api create() {
            return new Api(1);
        }
    }

    static class Method {
        void call() {
            Api.method();
        }
    }
}
