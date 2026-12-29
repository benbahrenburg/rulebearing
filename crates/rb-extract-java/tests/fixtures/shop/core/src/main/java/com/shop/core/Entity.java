package com.shop.core;

import java.io.Serializable;

public abstract class Entity implements Serializable, Comparable<Entity> {
    protected long id;
    static volatile int created;

    static {
        created = 1;
    }

    protected Entity(long id) {
        this.id = id;
    }

    public final long id() {
        return id;
    }

    abstract void touch() throws java.io.IOException;

    synchronized void lock() {}

    @Override
    public int compareTo(Entity other) {
        return Long.compare(id, other.id);
    }
}
