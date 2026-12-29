package com.shop.logging;

import java.util.logging.Logger;

class LogsWithJul {
    private static final Logger LOG = Logger.getLogger("jul");

    void run() {
        LOG.info("run");
    }
}
