PRAGMA secure_delete=ON;
CREATE TABLE IF NOT EXISTS notes(
 id INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT, topic TEXT, text TEXT, source TEXT,
 seq INTEGER, manual INTEGER, enabled INTEGER, rev INTEGER, updated INTEGER,
 UNIQUE(scope,text));
CREATE INDEX IF NOT EXISTS scoped ON notes(scope,enabled,topic);
CREATE INDEX IF NOT EXISTS author ON notes(source,seq);
CREATE TABLE IF NOT EXISTS note_turn(
 note INTEGER PRIMARY KEY, sid TEXT, seq INTEGER, turn INTEGER);
CREATE VIRTUAL TABLE IF NOT EXISTS lookup USING fts5(words,concepts,tokenize='unicode61');
CREATE TABLE IF NOT EXISTS activity(
 id INTEGER PRIMARY KEY, note INTEGER, action TEXT, stamp INTEGER, sid TEXT, seq INTEGER);
CREATE TABLE IF NOT EXISTS undo(
 note INTEGER PRIMARY KEY, previous TEXT);
CREATE TABLE IF NOT EXISTS settings(name TEXT PRIMARY KEY,value INTEGER);
CREATE TABLE IF NOT EXISTS chats(
 sid TEXT PRIMARY KEY, scope TEXT, paused INTEGER DEFAULT 0, seq INTEGER DEFAULT -1,
 excluded TEXT DEFAULT '[]', receipt TEXT DEFAULT '[]', budget INTEGER DEFAULT 0,
 shortened INTEGER DEFAULT 0);
