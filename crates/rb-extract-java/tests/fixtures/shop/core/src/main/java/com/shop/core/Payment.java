package com.shop.core;

public sealed interface Payment permits Payment.Card, Payment.Cash {
    Money amount();

    record Card(Money amount) implements Payment {}

    final class Cash implements Payment {
        @Override
        public Money amount() {
            return Money.ZERO;
        }
    }
}
