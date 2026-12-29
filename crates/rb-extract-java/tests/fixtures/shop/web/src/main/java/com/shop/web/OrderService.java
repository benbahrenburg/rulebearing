package com.shop.web;

import com.shop.core.Audited;
import com.shop.core.Entity;
import com.shop.core.Money;
import com.shop.core.Order;
import com.shop.core.Repository;
import com.shop.core.Status;
import com.vendor.Component;
import com.vendor.Kit;
import java.io.IOException;
import java.util.List;
import java.util.function.Function;
import java.util.function.Supplier;
import org.absent.Gone;

@Component
public class OrderService extends Kit implements Supplier<Money> {
    @Audited private Repository<Order> orders;
    private static Gone gone;

    <E extends Exception> void run(@Audited String name, int[] counts) throws IOException, E {
        Function<Order, Money> total = Order::total;
        Runnable later = () -> {
            Supplier<Status> inner = () -> orders.first().status;
            inner.get();
        };
        later.run();
        total.apply(orders.find(1));
        // Inherited: used through Order, declared in Entity.
        orders.find(2).id();
        // Inherited from a jar.
        start(name);
        int[] copy = counts.clone();
        Order[] many = new Order[copy.length];
        many.clone();
    }

    Object checks(Object value) {
        if (value instanceof Order order) {
            order.status = Status.PAID;
            return Entity.class;
        }
        try {
            return Class.forName("x");
        } catch (ClassNotFoundException e) {
            return Order[].class;
        }
    }

    int choose(Status status) {
        switch (status) {
            case OPEN:
                return 1;
            default:
                return 2;
        }
    }

    @Override
    public Money get() {
        return new Object() {
            Money zero() {
                return Money.ZERO;
            }
        }.zero();
    }

    void local() {
        class Local {
            OrderService service = OrderService.this;
        }
        new Local();
        new Inner().new Deep();
    }

    class Inner {
        class Deep {}
    }

    protected static class Nested {
        List<Inner> inners;
    }
}
