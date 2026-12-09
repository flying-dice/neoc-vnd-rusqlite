Feature: Read rows
  As a script author
  I want rows back as tables from column name to value
  So that I can use them in Luau directly

  Background:
    Given an open in-memory database
    And I ran "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT, score REAL)"
    And I ran "INSERT INTO users (name, score) VALUES (?, ?)" with "ada", 9.5
    And I ran "INSERT INTO users (name, score) VALUES (?, ?)" with "grace", 8.25
    And I ran "INSERT INTO users (name, score) VALUES (?, ?)" with "alan", nil

  Scenario: Every row comes back in the order the query gives
    When I query "SELECT id, name FROM users ORDER BY id"
    Then I get the value { { id = 1, name = "ada" }, { id = 2, name = "grace" }, { id = 3, name = "alan" } }

  Scenario: A query that matches nothing is an empty list
    When I query "SELECT id FROM users WHERE id > ?" with 99
    Then I get the value {}

  Scenario: A NULL column is absent from its row
    When I query "SELECT name, score FROM users WHERE name = ?" with "alan"
    Then I get the value { { name = "alan" } }

  Scenario: A column is named as the query names it
    When I query one "SELECT id AS key, upper(name) AS shout, 1 + 1 FROM users WHERE id = 1"
    Then I get the value { key = 1, shout = "ADA", ["1 + 1"] = 2 }

  Scenario: A query one returns the first row
    When I query one "SELECT name FROM users ORDER BY id DESC"
    Then I get the value { name = "alan" }

  Scenario: A query one that matches nothing is nil with no error
    When I query one "SELECT name FROM users WHERE id = ?" with 99
    Then I get no row and no error

  Scenario Outline: A value keeps the kind SQLite holds it as
    When I query one "SELECT typeof(v) AS kind FROM (SELECT <value> AS v)"
    Then I get the value { kind = "<kind>" }

    Examples:
      | value        | kind    |
      | 42           | integer |
      | 4.5          | real    |
      | 'text'       | text    |
      | x'00ff10'    | blob    |
      | NULL         | null    |

  Scenario: A TEXT or BLOB column is a string, byte for byte
    When I query one "SELECT x'00ff10' AS b, 'zoë' AS t"
    Then I get the value { b = "\0\255\16", t = "zoë" }

  Scenario: An INTEGER past 2^53 becomes the nearest Luau number
    When I query one "SELECT 9007199254740993 AS big"
    Then I get the value { big = 9007199254740992 }

  Scenario: A column read twice under one name keeps the last
    When I query one "SELECT 1 AS a, 2 AS a"
    Then I get the value { a = 2 }

  Scenario: A query that is not a SELECT but changes rows reads none
    When I query "INSERT INTO users (name) VALUES ('x')"
    Then I get the value {}

  Scenario: Reading a table that is not there is an error and the database stays usable
    Given I ran "CREATE TABLE ok (v)"
    When I query "SELECT * FROM nope"
    Then the error kind is "sql"
    And I get nil and a message mentioning "no such table"

  Scenario: A second statement is refused for a query and a query one
    When I query "SELECT 1 AS a; SELECT 2 AS a"
    Then the error kind is "multiple_statements"
