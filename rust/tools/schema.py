"""Writes src/schema.sql, which a new library starts with: the tables of the C# version, as in the recorded database."""
import pathlib
import sqlite3

here = pathlib.Path(__file__).parent.parent
database = sqlite3.connect(f'file:{here}/reference/recorded/test.db?mode=ro', uri=True)
parts = [
    sql.strip() + ';'
    for name, sql in database.execute(
        "SELECT name, sql FROM sqlite_master WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' ORDER BY type DESC, rowid"
    )
]
for row in database.execute('SELECT MigrationId, ProductVersion FROM __EFMigrationsHistory ORDER BY MigrationId'):
    parts.append('INSERT INTO __EFMigrationsHistory VALUES ({});'.format(', '.join(f"'{word}'" for word in row)))
(here / 'src/schema.sql').write_text('\n'.join(parts) + '\n')
