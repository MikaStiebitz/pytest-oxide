from pathlib import Path

BASE = Path(__file__).parent
SECRET_KEY = "fixture"
USE_TZ = True
INSTALLED_APPS = ["django.contrib.contenttypes", "django.contrib.auth", "shop"]
DATABASES = {
    "default": {
        "ENGINE": "django.db.backends.sqlite3",
        "NAME": BASE / "db.sqlite3",
        # A file database: parallel workers would collide without a per-worker name.
        "TEST": {"NAME": str(BASE / "test.sqlite3")},
    }
}
