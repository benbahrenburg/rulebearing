using Shop.SharedKernel;

namespace Shop.Shipping;

public sealed class Label
{
    public Money Postage() => new(3);
}
