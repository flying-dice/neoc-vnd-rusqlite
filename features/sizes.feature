Feature: Results and values of every size
  As the author of a script that reads and writes a lot of data
  I want large result sets and large values to come back whole
  So that I can trust the module with a report as with a lookup

  Background:
    Given an open in-memory database

  Scenario Outline: A query returns <count> rows
    Given a table numbers holding the whole numbers 1 to <count> and their labels
    When I count the rows of numbers read by one query
    Then I get the value <count>

    Examples:
      | count  |
      | 1      |
      | 100    |
      | 10000  |
      | 100000 |

  Scenario: The last row of a large result is the last row
    Given a table numbers holding the whole numbers 1 to 100000 and their labels
    When I query one "SELECT n, label FROM numbers ORDER BY n DESC"
    Then I get the value { n = 100000, label = "row-100000" }

  Scenario Outline: A string of <megabytes> MB is stored and read back whole
    When I store a string of <megabytes> MB and read it back
    Then I get the value true

    Examples:
      | megabytes |
      | 1         |
      | 8         |
