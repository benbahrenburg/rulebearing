package com.shop.logging;

import java.util.logging.Level;

class LogsWithPlatform {
    private static final System.Logger LOG = System.getLogger("platform");

    void run(java.util.logging.Logger given) {
        LOG.log(System.Logger.Level.INFO, "run");
        given.log(Level.INFO, "a logger of java.util.logging that no field here holds");
    }
}
