using Shop.SharedKernel;

namespace Shop.Billing;

public sealed class Tariff
{
    public Money Standard() => new(10);
}
