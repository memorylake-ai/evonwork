"""Route new work to EvonWork and preserve the identity of signed artifacts."""

from release_qualification import BASE_COMMIT, version

REPO = "memorylake-ai/evonwork"
ARCHIVE = "flyinweb/evoninfer"
BASE_TAG = "v0.9.0"


def repository(tag):
    """The original publisher owns all installer signatures up to the snapshot."""
    return ARCHIVE if version(tag) <= version(BASE_TAG) else REPO


def release_url(tag):
    """Select the repository that hosts this exact signed installer."""
    return f"https://github.com/{repository(tag)}"


def source_ref(tag):
    """Link the first snapshot without recreating its historical Git tag."""
    return BASE_COMMIT if tag == BASE_TAG else tag
