"""Use the same provider wiring for the desktop, background and CLI processes."""


def main():
    """Register packaged local capabilities before selecting a provider."""
    from evoninfer import cli

    return cli.main()
