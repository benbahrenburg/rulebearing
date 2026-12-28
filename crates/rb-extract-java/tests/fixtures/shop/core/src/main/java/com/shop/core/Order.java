package com.shop.core;

import java.util.List;

@Audited(value = {"a", "b"}, status = Status.PAID, type = Money.class, level = 3)
public class Order extends Entity {
    private final List<? extends Line> lines;
    public transient Status status = Status.OPEN;

    public Order(long id, List<Line> lines) {
        super(id);
        this.lines = lines;
    }

    @Override
    void touch() {}

    public Money total() {
        Money total = Money.ZERO;
        for (Line line : lines) {
            total = total.plus(line.price());
        }
        return total;
    }

    /** A member record. */
    public record Line(String sku, Money price) {}
}
