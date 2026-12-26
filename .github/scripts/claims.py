"""Alias for claim.py: the claim bot logic."""
import claim  # noqa: F401
from claim import *  # noqa: F401,F403
import sys
sys.modules[__name__] = sys.modules["claim"]
