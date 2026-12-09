Feature: Change data with a statement
  As a script author
  I want to run one statement and be told how many rows it changed, or why it failed
  So that I can write, update and delete rows and handle a refusal without a crash

  Background:
    Given an open in-memory database
    And I ran "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT UNIQUE NOT NULL, age INTEGER)"

  Scenario: A statement that changes no rows reports 0
    When I execute "CREATE TABLE other (v)"
    Then I get the value 0

  Scenario: An insert reports one row
    When I execute "INSERT INTO users (name, age) VALUES (?, ?)" with "ada", 36
    Then I get the value 1

  Scenario: An update and a delete report every row they changed
    Given I ran "INSERT INTO users (name, age) VALUES (?, ?)" with "ada", 36
    And I ran "INSERT INTO users (name, age) VALUES (?, ?)" with "grace", 36
    And I ran "INSERT INTO users (name, age) VALUES (?, ?)" with "alan", 41
    When I execute "UPDATE users SET age = age + 1 WHERE age = ?" with 36
    Then I get the value 2

  Scenario: A delete that matches nothing reports 0
    When I execute "DELETE FROM users WHERE id = ?" with 99
    Then I get the value 0

  Scenario Outline: A refused change is reported with its kind, not raised
    Given I ran "INSERT INTO users (name, age) VALUES (?, ?)" with "ada", 36
    When I execute "<sql>"
    Then the error kind is "<kind>"

    Examples:
      | sql                                      | kind       |
      | INSERT INTO users (name) VALUES ('ada')  | constraint |
      | INSERT INTO users (age) VALUES (1)       | constraint |
      | NOT VALID SQL                            | sql        |
      | INSERT INTO missing VALUES (1)           | sql        |

  Scenario: A unique constraint names the column and carries SQLite's extended code
    Given I ran "INSERT INTO users (name) VALUES ('ada')"
    When I execute "INSERT INTO users (name) VALUES ('ada')"
    Then the error field code is 2067
    And I get nil and a message mentioning "UNIQUE constraint failed: users.name"

  Scenario: A syntax error names the operation and carries the result code
    When I execute "NOT VALID SQL"
    Then the error field code is 1
    And the error op is "rusqlite.Database:execute"
    And I get nil and a message mentioning "syntax error"

  Scenario: Executing a statement that returns rows is an error
    When I execute "SELECT 1"
    Then the error kind is "other"

  Scenario: A script is not a statement: a second statement is refused and nothing runs
    When I execute "CREATE TABLE a (x); CREATE TABLE b (x)"
    Then the error kind is "multiple_statements"

  Scenario: Neither of the two statements was run
    Given I tried "CREATE TABLE a (x); CREATE TABLE b (x)"
    When I query "SELECT count(*) AS n FROM sqlite_master WHERE name IN ('a', 'b')"
    Then I get the value { { n = 0 } }

  Scenario Outline: SQL that is empty or only a comment is refused
    When I execute "<sql>"
    Then the error kind is "empty_sql"

    Examples:
      | sql                |
      |                    |
      | -- just a comment  |
      | /* block */        |

  Scenario: A transaction commits and rolls back through ordinary statements
    Given I ran "BEGIN"
    And I ran "INSERT INTO users (name) VALUES ('ada')"
    And I ran "ROLLBACK"
    And I ran "BEGIN"
    And I ran "INSERT INTO users (name) VALUES ('grace')"
    And I ran "COMMIT"
    When I query "SELECT name FROM users"
    Then I get the value { { name = "grace" } }

  Scenario: A foreign key is a constraint once SQLite is told to enforce it
    Given I ran "PRAGMA foreign_keys = ON"
    And I ran "CREATE TABLE posts (id INTEGER PRIMARY KEY, author INTEGER NOT NULL REFERENCES users(id))"
    When I execute "INSERT INTO posts (author) VALUES (?)" with 42
    Then the error kind is "constraint"
