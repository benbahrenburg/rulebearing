namespace Shop.Domain.Entities;

public sealed class Order
{
    public Order(int id) => Id = id;

    public int Id { get; }

    public string Reference { get; init; } = "";
}
