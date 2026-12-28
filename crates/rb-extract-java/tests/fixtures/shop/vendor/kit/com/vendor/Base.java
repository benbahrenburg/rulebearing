package com.vendor;

public abstract class Base implements AutoCloseable {
    protected void start(String name) {}

    @Override
    public void close() {}
}
