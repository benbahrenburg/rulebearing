package com.shop.streams;

import java.io.PrintStream;
import java.io.PrintWriter;

class Reads {
    /** Not a Throwable, so its own printStackTrace() is not one. */
    static class Report {
        void printStackTrace() {
            // nothing to print
        }
    }

    int in(PrintStream given, Report report, Exception e) throws java.io.IOException {
        given.println("given");
        report.printStackTrace();
        e.printStackTrace(new PrintWriter(given));
        return System.in.read();
    }
}
