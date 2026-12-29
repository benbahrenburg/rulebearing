"""What the API sends back."""


class Order:
    """One order, as the API shows it."""

    def __init__(self, number: int) -> None:
        """Keeps the order's number."""
        self.number = number
