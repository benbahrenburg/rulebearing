namespace Shop.Application.Orders;

internal sealed class CreateOrderHandler : OrderHandler
{
    public string Handle() => Accepted;
}
