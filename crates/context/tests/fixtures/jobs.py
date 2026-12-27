from __future__ import annotations
import os, sys as system
from .models import (
    Job,
    Result,
)

MAX_RETRIES: int = 3
_cache = {}


# Runs jobs.
@dataclass(frozen=True)
class Runner(Base, metaclass=Meta):
    """Doc."""

    name: str

    class Settings:
        def load(self):
            pass

    @property
    @cached
    def ready(self) -> bool:
        return True

    async def run(
        self,
        job: Job,
        *,
        retries: int = MAX_RETRIES,
    ) -> Result:
        def attempt(n):
            return n
        return attempt(retries)

    def _hidden(self): ...


def größe(müll: dict[str, int]) -> int:
    return len(müll)
