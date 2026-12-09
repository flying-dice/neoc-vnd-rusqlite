Feature: Open a SQLite database
  As a script author
  I want to open a database in memory or in a file
  So that I can keep data for a moment or across runs

  Scenario: A database in memory opens
    Given an open in-memory database
    And I ran "CREATE TABLE t (v INTEGER)"
    When I query "SELECT name FROM sqlite_master WHERE type = 'table'"
    Then I get the value { { name = "t" } }

  Scenario: A file is created when it does not exist, and what was saved is there when it is opened again
    Given a database file named notes.db in a temporary folder
    And I ran "CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT)"
    And I ran "INSERT INTO notes (body) VALUES (?)" with "remember"
    And the database is closed
    And the database is opened again
    When I query one "SELECT id, body FROM notes"
    Then I get the value { id = 1, body = "remember" }

  Scenario: A file URI is read as one
    When I open the path file:uri_probe?mode=memory&cache=private
    Then I get a database

  Scenario: A path in a folder that does not exist cannot be opened
    Given a database in a temporary folder that does not exist
    When I open the database
    Then the error kind is "cannot_open"

  Scenario: The error names the path and what SQLite said
    Given a database in a temporary folder that does not exist
    When I open the database
    Then I get nil and a message mentioning "cannot open"
    And the error op is "rusqlite.open"

  Scenario: Closing a database refuses later calls, and closing again does nothing
    Given an open in-memory database
    When I close the database twice and use it
    Then the error kind is "closed"
    And the error op is "rusqlite.Database:query"

  Scenario: A database another connection holds locked is busy
    Given a database file named shared.db in a temporary folder
    And I ran "CREATE TABLE t (v)"
    And a second connection to the same file that does not wait for a lock
    And I ran "BEGIN IMMEDIATE"
    When the second connection executes "BEGIN IMMEDIATE"
    Then the error kind is "busy"
