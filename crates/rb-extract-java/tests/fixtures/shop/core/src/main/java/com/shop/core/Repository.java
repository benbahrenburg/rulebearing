package com.shop.core;

public interface Repository<T extends Entity> {
    T find(long id);

    default T first() {
        return find(1);
    }
}
