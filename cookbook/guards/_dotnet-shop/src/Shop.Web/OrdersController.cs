using Microsoft.AspNetCore.Mvc;

namespace Shop.Web.Controllers;

public sealed class OrdersController : ControllerBase
{
    public string Get() => "orders";
}
