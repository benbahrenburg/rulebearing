package com.shop.web;

import com.shop.application.ShowOrder;
import java.util.logging.Logger;

public final class OrderPage {
  private static final Logger LOG = Logger.getLogger("web");
  private final ShowOrder show;

  public OrderPage(ShowOrder show) {
    this.show = show;
  }

  public String html(String id) {
    LOG.fine(id);
    return "<p>" + show.run(id).cents() + "</p>";
  }
}
