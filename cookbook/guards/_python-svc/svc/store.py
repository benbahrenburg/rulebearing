"""Where the orders live, outside the public surface."""


def load() -> list[str]:
    """Every stored order."""
    return ["first", "second"]


def loadArchive() -> list[str]:
    """Not under ``svc.api``, so the recipe does not select it."""
    return []
