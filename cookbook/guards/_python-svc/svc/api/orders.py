"""Orders, as the API serves them."""

from svc.store import load


def list_orders() -> list[str]:
    """Every order."""
    return load()


def getOrder(number: int) -> str:
    """One order, under a name that is not snake case."""
    return load()[number]


def _parseNumber(text: str) -> int:
    """A private helper, which the recipe leaves alone."""
    return int(text)
