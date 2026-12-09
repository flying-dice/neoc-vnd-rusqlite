Feature: Treat values as data and refuse hostile SQL safely
  As the author of a script that handles input I do not control
  I want values bound as data, a second statement refused, and failures reported, not crashed
  So that hostile input cannot rewrite my queries or take the script down

  Background:
    Given an open in-memory database
    And I ran "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)"
    And I ran "INSERT INTO users (name) VALUES ('ada')"

  Scenario: Hostile text bound as a parameter is only text
    When I execute "INSERT INTO users (name) VALUES (?)" with "x'); DROP TABLE users; --"
    Then I get the value 1

  Scenario: The table is still there after hostile text was bound
    Given I ran "INSERT INTO users (name) VALUES (?)" with "x'); DROP TABLE users; --"
    When I query "SELECT name FROM users ORDER BY id"
    Then I get the value { { name = "ada" }, { name = "x'); DROP TABLE users; --" } }

  Scenario: A search with an always-true text matches nothing
    When I query "SELECT name FROM users WHERE name = ?" with "' OR '1'='1"
    Then I get the value {}

  Scenario: A second statement joined to a query is refused and does not run
    Given I tried "SELECT 1; DROP TABLE users"
    When I query "SELECT name FROM users"
    Then I get the value { { name = "ada" } }

  Scenario: Text with a NUL byte is kept whole
    Given I ran "INSERT INTO users (name) VALUES (?)" with "a\0b"
    When I query one "SELECT length(CAST(name AS BLOB)) AS bytes, name FROM users WHERE id = 2"
    Then I get the value { bytes = 3, name = "a\0b" }

  Scenario: Invalid UTF-8 is stored as a blob, never refused
    When I execute "INSERT INTO users (name) VALUES (?)" with "\192\175"
    Then I get the value 1

  Scenario: A placeholder count that does not match is refused whatever the values are
    When I execute "INSERT INTO users (name) VALUES (?)" with "a", "b"
    Then the error kind is "parameter_count"

  Scenario: SQL made of stray characters is reported, not raised
    When I execute "\255\254\0"
    Then the error kind is "sql"
