using Microsoft.AspNetCore.Mvc;

namespace Shop.Web.Controllers;

public sealed class Customers : ControllerBase
{
    public string Get() => "customers";
}
