using Shop.Orders;

namespace Shop.Billing;

public sealed class Refund
{
    public PlaceOrder? Order { get; init; }
}
