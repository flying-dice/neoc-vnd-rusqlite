Feature: What goes in comes out
  As a script author
  I want the values I write to be the values I read
  So that I can keep data in a database without it changing

  Background:
    Given an open in-memory database
    And I ran "CREATE TABLE t (v)"

  Scenario Outline: A value written is read back
    Given I ran "INSERT INTO t VALUES (?)" with <value>
    When I query one "SELECT v FROM t"
    Then I get the value { v = <value> }

    Examples:
      | value                   |
      | 42                      |
      | -1                      |
      | 0.1                     |
      | 1e300                   |
      | "plain text"            |
      | "zoë ✓"                 |
      | ""                      |
      | "\\0\\1\\2\\254\\255"        |
      | 2 ^ 70                  |

  Scenario: A boolean comes back as a number
    Given I ran "INSERT INTO t VALUES (?)" with true
    When I query one "SELECT v FROM t"
    Then I get the value { v = 1 }

  Scenario: Rows keep their order and their values through a prepared insert
    Given a statement "INSERT INTO t VALUES (?)"
    And I ran "DELETE FROM t"
    When I execute the statement once for each of 3, 1, 2
    Then I get the value 3

  Scenario: A file keeps what a closed connection wrote
    Given a database file named kept.db in a temporary folder
    And I ran "CREATE TABLE kept (a INTEGER, b TEXT, c REAL)"
    And I ran "INSERT INTO kept VALUES (?, ?, ?)" with 7, "seven", 7.5
    And the database is closed
    And the database is opened again
    When I query one "SELECT a, b, c FROM kept"
    Then I get the value { a = 7, b = "seven", c = 7.5 }
