<?php

// SIG as it is installed, or with the classes of a patched copy (SDB_SIG_PATCHED) in place of its own.
require getenv('SIG_DIR') . '/vendor/autoload.php';
foreach (getenv('SDB_SIG_PATCHED') ? glob(getenv('SDB_SIG_PATCHED') . '/app/Import/*.php') : [] as $classe) {
    require_once $classe;
}
