using Shop.Billing;
using Shop.SharedKernel;

namespace Shop.Orders;

public sealed class PlaceOrder
{
    public Money Price() => new Tariff().Standard();
}
