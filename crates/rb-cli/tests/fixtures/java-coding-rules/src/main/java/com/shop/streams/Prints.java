package com.shop.streams;

class Prints {
    void out() {
        System.out.println("out");
    }

    static class ToErr {
        void err() {
            System.err.println("err");
        }
    }

    static class Trace {
        void trace(IllegalStateException e) {
            e.printStackTrace();
        }
    }

    static class OwnTrace {
        static class Failure extends IllegalStateException {
            private static final long serialVersionUID = 1;
        }

        void trace(Failure e) {
            e.printStackTrace();
        }
    }
}
