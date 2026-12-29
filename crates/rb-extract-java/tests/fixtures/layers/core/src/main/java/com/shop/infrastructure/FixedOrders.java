package com.shop.infrastructure;

import com.shop.domain.Order;
import com.shop.domain.Orders;

final class FixedOrders implements Orders {
  @Override
  public Order byId(String id) {
    return new Order(id, 100);
  }
}
