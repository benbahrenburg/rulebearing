package com.shop.application;

import com.shop.domain.Order;
import com.shop.domain.Orders;

public final class ShowOrder {
  private final Orders orders;

  public ShowOrder(Orders orders) {
    this.orders = orders;
  }

  public Order run(String id) {
    return orders.byId(id);
  }
}
